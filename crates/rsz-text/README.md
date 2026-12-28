# rsz-text

The reader of MaSzyna's text formats: `.scn`, `.scm`, `.inc`, `.ctr`, `.fiz`, `.mmd`, `.mat`, `.t3d`. It takes a text apart into
tokens, leaves the comments out, follows `include` with its parameters, decodes Windows-1250 and UTF-8, and knows the file
and the line of every token. It also has the `Diagnostics` which all parser crates share. It is a port of
`utilities/parser.cpp` and does no I/O of its own.

```rust
let diagnostics = Diagnostics::default();
// `files` implements `Files`: the VFS, or `MemoryFiles` in tests
let mut reader = Reader::open(&files, "scenery/", "main.scn", &diagnostics)?.with_random(&mut rng);
while let Some(token) = reader.token() {                // in lower case; token_cased() keeps the case
    match token.text {
        "range:" => lamp.range = reader.read("the range of the lamp").unwrap_or(lamp.range),
        "position:" => lamp.position = reader.vec3("the position of the lamp").unwrap_or_default(),
        "sound:" => lamp.sound = reader.pick_name(&Breaks::COMMAS),   // one of [ a b c ]
        other => {
            let message = format!("unknown key \"{other}\"");
            reader.report(Severity::Warning, message);  // at the file and line of the token
        }
    }
}
```

- **Typed reads** (`read::<T>`, `vec3`, `text`, `expect`) report a fault themselves and give `None`; the token is taken, so the
  caller puts its default there and goes on. A keyword enumeration becomes readable by implementing `FromToken`.
- **Messages**: a fault is told with `report(severity, text)`, or with `tell(severity, Message)` when it is to be shown in other
  languages: `Message::new("vehicle.unknown-key", "{section} {key} is unknown here").with("section", ..).with("key", ..)`. The
  `Diagnostic` then has, beside the English text, a `Phrase`: the key, which never changes, and the arguments. The key is the
  crate and the fault. The Polish texts are in one table in `rsz-check` (its README tells how to add one).
- **Places**: `place()` remembers where a thing begins, with the files around it, and `report_at` or `tell_at` tell of it
  later, when the reader has gone on.
- **Lines**: `.fiz` files are read with `line()`. Other separators go to `token_with` and `read_with`.
- **Looking ahead**: `peek()`, `put_back()`, and `insert_text()` for text to be read before the rest.
- **Includes**: `on_include` is asked about every directive and may leave the file out or give other bytes. That is how a caller
  skips the overhead line (`Include::is_traction`) or takes the terrain (`Include::is_terrain`) to read it elsewhere.
- **Vehicles**: an `.mmd` file is read with `Reader::open(files, folder, name, ..)?.with_parameters([p1, p2, p3])` and
  `with_random_includes()`; the original does it with a text which includes the file, and its faults then name that text.
- **Large files**: give `FileBytes::new` a memory map. `rest()`, `Rest::split_at()` and `Reader::from_rest()` split one file among
  threads; each thread has its own `Diagnostics`, put together with `merge`.

## Where it differs from the C++

The tokens are the same; `src/scan_tests.rs` has the checksum of the C++ test over 4000 random texts, and
4000 files of an installation (453 MB, ASCII, includes not followed) gave the same tokens as the C++ tokenizer. On purpose different:

- a token tells the line it begins in, not the one the reading got to;
- `keep_includes()` also holds for texts read line by line and for texts put in with `insert_text`;
- a directive left out in a text read line by line does not take the lines after it along;
- an empty set inside of a set, `[ a [ ] b ]`, does not end the outer one;
- an included file which is empty is no fault;
- there are limits on the depth and the number of includes and on the bytes they have together (32 GiB; the heaviest scenery seen
  includes 7.3 GB), the number and size of parameters, and the size of sets.

Of the severities: an error means that something is lost. What the original takes without a word is a warning at most, such as a
word in the place of a number (it is a 0 there) or an include without its `end`, which takes its parameters up to the end of the
text and works. In a text read by lines that `end` may stand on the next line, and nothing is told.

Kept, for content may rely on it: empty quotes give no token; `1,5` is 1 and `12abc` is 12 (with a warning); a missing parameter is
`none`, and so is anything like `(part)` in a file included with parameters; a file included without parameters gets those of the
file around it; read line by line, any line which begins with the letters `include` is the directive.

## Speed

`cargo test --release -p rsz-text --test installation -- --ignored --nocapture --test-threads 1` measures it on the
installation in `RSZ_MASZYNA_DIR`. One thread on 200 MB of terrain gave about 420 MB/s for tokens and 190 to 260 MB/s with the
numbers read, where the C++ tokenizer gave about 200 MB/s for tokens alone; the machine was busy, so these vary.
All 86 files above 20 MB, 14.8 GB together, took 20 s with three threads, reading from the disk included.

## Missing

- `addCommentStyle`, other comment marks: nothing in the game calls it.
- `parser_tape`, the recording of tokens for the scenery cache, and the hooks of the world format (`substituteIncludes`).
- What only the scenery editor uses: byte offsets of tokens and of include directives, scenery layers.
- `deserialize_map`, for the sound overrides: read a token, then the rest of the line with `Breaks::new(b"\n")`.
- A file is one slice of memory. There is no reading in pieces from a stream, so a compressed file has to be unpacked first.
- Hexadecimal numbers: the colours of lights in base 16 are for the crate which reads them.
