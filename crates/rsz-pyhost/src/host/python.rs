// SPDX-License-Identifier: MPL-2.0
//! The interpreter of the player's installation as a library loaded while running, so that nothing of Python is
//! needed to build. Only functions of the limited interface are used, which every version from 3.14 on has.
//!
//! `unsafe`, since a library in C is called: every pointer here is an object of the interpreter, only touched by the
//! thread which holds its lock. The process has one thread of its own, which holds it always.
#![allow(unsafe_code, non_snake_case)]

use std::ffi::{CStr, CString, c_char, c_int, c_longlong, c_void};
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};

use libloading::Library;

use crate::values::{Value, Values};

/// `PyObject *`
pub(super) type Raw = *mut c_void;

/// `PyMethodDef`, the same in every version.
#[repr(C)]
struct Method {
    name: *const c_char,
    function: unsafe extern "C" fn(Raw, Raw) -> Raw,
    flags: c_int,
    doc: *const c_char,
}

/// `METH_VARARGS`
const ARGUMENTS_IN_A_TUPLE: c_int = 1;
/// `Py_file_input`
const WHOLE_FILE: c_int = 257;

macro_rules! api {
    ($($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        /// The functions of the library.
        struct Api {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
            /// `PyExc_OSError` and the like are pointers to pointers.
            os_error: *mut Raw,
            _library: Library,
        }

        impl Api {
            fn load(library: Library) -> Result<Self, String> {
                // SAFETY: the types are those of the headers of CPython 3.14.
                unsafe {
                    Ok(Self {
                        $($name: *library
                            .get(concat!(stringify!($name), "\0").as_bytes())
                            .map_err(|_| concat!("it has no ", stringify!($name), "; RuSzyna needs 3.14 or later"))?,)*
                        os_error: *library.get(b"PyExc_OSError\0").map_err(|error| error.to_string())?,
                        _library: library,
                    })
                }
            }
        }
    };
}

api! {
    PyInitConfig_Create() -> *mut c_void;
    PyInitConfig_Free(*mut c_void);
    PyInitConfig_GetError(*mut c_void, *mut *const c_char) -> c_int;
    PyInitConfig_SetInt(*mut c_void, *const c_char, i64) -> c_int;
    PyInitConfig_SetStr(*mut c_void, *const c_char, *const c_char) -> c_int;
    PyInitConfig_SetStrList(*mut c_void, *const c_char, usize, *const *const c_char) -> c_int;
    Py_InitializeFromInitConfig(*mut c_void) -> c_int;
    Py_IncRef(Raw);
    Py_DecRef(Raw);
    Py_CompileString(*const c_char, *const c_char, c_int) -> Raw;
    PyEval_EvalCode(Raw, Raw, Raw) -> Raw;
    PyImport_ImportModule(*const c_char) -> Raw;
    PyCFunction_NewEx(*mut Method, Raw, Raw) -> Raw;
    PyCapsule_New(*mut c_void, *const c_char, *const c_void) -> Raw;
    PyCapsule_GetPointer(Raw, *const c_char) -> *mut c_void;
    PyObject_CallObject(Raw, Raw) -> Raw;
    PyObject_Str(Raw) -> Raw;
    PyErr_GetRaisedException() -> Raw;
    PyErr_SetObject(Raw, Raw);
    PyDict_New() -> Raw;
    PyDict_SetItem(Raw, Raw, Raw) -> c_int;
    PyDict_GetItemString(Raw, *const c_char) -> Raw;
    PyList_New(isize) -> Raw;
    PyList_SetItem(Raw, isize, Raw) -> c_int;
    PyList_Size(Raw) -> isize;
    PyList_GetItem(Raw, isize) -> Raw;
    PyTuple_New(isize) -> Raw;
    PyTuple_SetItem(Raw, isize, Raw) -> c_int;
    PyTuple_Size(Raw) -> isize;
    PyTuple_GetItem(Raw, isize) -> Raw;
    PyFloat_FromDouble(f64) -> Raw;
    PyLong_FromLongLong(c_longlong) -> Raw;
    PyLong_AsLongLong(Raw) -> c_longlong;
    PyBool_FromLong(std::ffi::c_long) -> Raw;
    PyUnicode_FromStringAndSize(*const c_char, isize) -> Raw;
    PyUnicode_AsUTF8AndSize(Raw, *mut isize) -> *const c_char;
    PyBytes_FromStringAndSize(*const c_char, isize) -> Raw;
    PyBytes_AsStringAndSize(Raw, *mut *mut c_char, *mut isize) -> c_int;
}

/// A function the scripts can call: the arguments, and the result or the text of an `OSError` with its number.
pub(super) type Native<S> = fn(&S, &Python, &Arguments) -> Result<Object, (i64, String)>;

/// An object of the interpreter with a reference of its own. It is let go by [`Python::release`]; one which isn't is
/// lost, not broken.
#[derive(Clone, Copy)]
#[must_use = "a reference which has to be given away or released"]
pub(super) struct Object(NonNull<c_void>);

/// The interpreter.
pub(super) struct Python {
    api: Api,
}

/// What a native function was called with.
pub(super) struct Arguments<'p> {
    python: &'p Python,
    tuple: Raw,
}

impl Arguments<'_> {
    fn raw(&self, index: usize) -> Option<Raw> {
        // SAFETY: the tuple lives during the call; an index too large gives null with an error, which is taken away.
        unsafe {
            let item = (self.python.api.PyTuple_GetItem)(self.tuple, index as isize);
            if item.is_null() {
                self.python.forget_error();
                return None;
            }
            Some(item)
        }
    }

    pub fn text(&self, index: usize) -> Option<String> {
        self.python.text_of(self.raw(index)?)
    }

    pub fn number(&self, index: usize) -> Option<i64> {
        self.python.number_of(self.raw(index)?)
    }

    /// The bytes of a `bytes`, for the time of the call.
    pub fn bytes(&self, index: usize) -> Option<&[u8]> {
        self.python.bytes_of(self.raw(index)?)
    }
}

/// What the capsule given to every native function points to.
struct Context<S> {
    python: *const Python,
    state: *const S,
    function: Native<S>,
}

const CAPSULE: &CStr = c"ruszyna";

unsafe extern "C" fn trampoline<S>(capsule: Raw, tuple: Raw) -> Raw {
    // The capsule was made by `Python::function`, and its context lives as long as the process. To find the
    // interpreter one has to read the capsule, and to read the capsule one needs the interpreter: so the address of
    // the function which reads it stands before the context.
    READER.with(|reader| {
        let Some(read) = reader.get() else {
            return null_mut();
        };
        // SAFETY: a capsule of ours.
        let context = unsafe { read(capsule, CAPSULE.as_ptr()) }.cast::<Context<S>>();
        if context.is_null() {
            return null_mut();
        }
        // SAFETY: made by `function` with this very `S`, never freed.
        let (python, state, function) =
            unsafe { (&*(*context).python, &*(*context).state, (*context).function) };
        match function(state, python, &Arguments { python, tuple }) {
            Ok(object) => object.0.as_ptr(),
            Err((number, text)) => {
                python.raise(number, &text);
                null_mut()
            }
        }
    })
}

type ReadCapsule = unsafe extern "C" fn(Raw, *const c_char) -> *mut c_void;

thread_local! {
    /// `PyCapsule_GetPointer`, for the calls from C.
    static READER: std::cell::Cell<Option<ReadCapsule>> = const { std::cell::Cell::new(None) };
}

fn c_text(text: &str) -> Result<CString, String> {
    CString::new(text).map_err(|_| "a text with a zero in it".to_owned())
}

impl Python {
    /// Loads the library and starts the interpreter with the modules of the folders given, and nothing else.
    pub fn start(library: &Path, home: &Path, modules: &[String]) -> Result<Self, String> {
        let api = Api::load(open(library)?)?;
        let python = Self { api };
        READER.set(Some(python.api.PyCapsule_GetPointer));
        // SAFETY: the calls are those the documentation of `PyInitConfig` gives, in its order.
        unsafe {
            let config = (python.api.PyInitConfig_Create)();
            if config.is_null() {
                return Err("no memory for the interpreter".to_owned());
            }
            let result = python.configure(config, home, modules);
            let result = result.and_then(|()| {
                if (python.api.Py_InitializeFromInitConfig)(config) == 0 {
                    return Ok(());
                }
                let mut message = null();
                (python.api.PyInitConfig_GetError)(config, &mut message);
                Err(if message.is_null() {
                    "it doesn't start".to_owned()
                } else {
                    CStr::from_ptr(message).to_string_lossy().into_owned()
                })
            });
            (python.api.PyInitConfig_Free)(config);
            result?;
        }
        Ok(python)
    }

    /// # Safety
    /// `config` is a live `PyInitConfig`.
    unsafe fn configure(&self, config: *mut c_void, home: &Path, modules: &[String]) -> Result<(), String> {
        // isolated from the variables and the folders of the player from the start; `site` would run `.pth` files,
        // which old installations of the game have left behind
        let numbers = [
            (c"site_import", 0),
            (c"write_bytecode", 0),
            (c"install_signal_handlers", 0),
            (c"utf8_mode", 1),
            (c"user_site_directory", 0),
            (c"use_environment", 0),
            // else it asks the system for random numbers, which a process with so few rights isn't given
            (c"use_hash_seed", 1),
        ];
        for (name, value) in numbers {
            // SAFETY: a live configuration and a name ending with 0.
            if unsafe { (self.api.PyInitConfig_SetInt)(config, name.as_ptr(), value) } != 0 {
                return Err(format!("it knows no option {name:?}"));
            }
        }
        let home = c_text(&home.to_string_lossy())?;
        for name in [
            c"home",
            c"prefix",
            c"base_prefix",
            c"exec_prefix",
            c"base_exec_prefix",
        ] {
            // SAFETY: as above.
            if unsafe { (self.api.PyInitConfig_SetStr)(config, name.as_ptr(), home.as_ptr()) } != 0 {
                return Err(format!("it knows no option {name:?}"));
            }
        }
        let modules = modules
            .iter()
            .map(|folder| c_text(folder))
            .collect::<Result<Vec<_>, _>>()?;
        let pointers: Vec<_> = modules.iter().map(|folder| folder.as_ptr()).collect();
        // SAFETY: as above, with a list of as many texts as said.
        let result = unsafe {
            (self.api.PyInitConfig_SetStrList)(
                config,
                c"module_search_paths".as_ptr(),
                pointers.len(),
                pointers.as_ptr(),
            )
        };
        if result != 0 {
            return Err("it takes no list of folders".to_owned());
        }
        Ok(())
    }

    fn object(&self, raw: Raw) -> Result<Object, String> {
        NonNull::new(raw).map(Object).ok_or_else(|| self.error())
    }

    pub fn release(&self, object: Object) {
        // SAFETY: a reference of ours, given up here.
        unsafe { (self.api.Py_DecRef)(object.0.as_ptr()) };
    }

    fn forget_error(&self) {
        // SAFETY: gives the error to us, or null.
        let error = unsafe { (self.api.PyErr_GetRaisedException)() };
        if let Some(error) = NonNull::new(error) {
            self.release(Object(error));
        }
    }

    /// The text of the error raised, which is taken away.
    fn error(&self) -> String {
        // SAFETY: gives the error to us, or null; `PyObject_Str` gives a new text, or null.
        unsafe {
            let Some(error) = NonNull::new((self.api.PyErr_GetRaisedException)()) else {
                return "it failed without an error".to_owned();
            };
            let text = NonNull::new((self.api.PyObject_Str)(error.as_ptr())).map(Object);
            let result = text.and_then(|text| {
                let result = self.text_of(text.0.as_ptr());
                self.release(text);
                result
            });
            self.release(Object(error));
            self.forget_error();
            result.unwrap_or_else(|| "it failed with an error which can't be told".to_owned())
        }
    }

    fn raise(&self, number: i64, text: &str) {
        let Ok(arguments) = self.tuple(&[self.integer(number), self.text(text)]) else {
            return;
        };
        // SAFETY: the class is alive as long as the interpreter; the arguments are a tuple, of which the class is made.
        unsafe { (self.api.PyErr_SetObject)(*self.api.os_error, arguments.0.as_ptr()) };
        self.release(arguments);
    }

    /// Runs a source in new globals, which hold the functions given, and returns the globals.
    pub fn run(&self, source: &str, name: &str, given: &[(&str, Object)]) -> Result<Object, String> {
        let (source, name) = (c_text(source)?, c_text(name)?);
        // SAFETY: texts ending with 0; every result is checked.
        unsafe {
            let builtins = self.object((self.api.PyImport_ImportModule)(c"builtins".as_ptr()))?;
            let globals = self.object((self.api.PyDict_New)())?;
            self.put(globals, "__builtins__", Ok(builtins))?;
            for &(name, object) in given {
                self.put(globals, name, Ok(object))?;
            }
            let code = self.object((self.api.Py_CompileString)(
                source.as_ptr(),
                name.as_ptr(),
                WHOLE_FILE,
            ))?;
            let raw = globals.0.as_ptr();
            let result = self.object((self.api.PyEval_EvalCode)(code.0.as_ptr(), raw, raw));
            self.release(code);
            self.release(result?);
            Ok(globals)
        }
    }

    /// Something in the globals, borrowed from them.
    pub fn find(&self, globals: Object, name: &str) -> Result<Object, String> {
        let text = c_text(name)?;
        // SAFETY: a dictionary and a text ending with 0; the result is borrowed, so it gets a reference of its own.
        unsafe {
            let raw = (self.api.PyDict_GetItemString)(globals.0.as_ptr(), text.as_ptr());
            let found = NonNull::new(raw).ok_or_else(|| format!("there is no `{name}`"))?;
            (self.api.Py_IncRef)(raw);
            Ok(Object(found))
        }
    }

    /// A function of ours for the scripts. Its context lives as long as the process, as does the interpreter.
    pub fn function<S: 'static>(
        &'static self,
        name: &'static CStr,
        state: &'static S,
        function: Native<S>,
    ) -> Result<Object, String> {
        let context = Box::leak(Box::new(Context {
            python: self,
            state,
            function,
        }));
        let method = Box::leak(Box::new(Method {
            name: name.as_ptr(),
            function: trampoline::<S>,
            flags: ARGUMENTS_IN_A_TUPLE,
            doc: null(),
        }));
        // SAFETY: both leaked, so they live as long as the function.
        unsafe {
            let capsule = self.object((self.api.PyCapsule_New)(
                (&raw mut *context).cast(),
                CAPSULE.as_ptr(),
                null(),
            ))?;
            let result = self.object((self.api.PyCFunction_NewEx)(
                method,
                capsule.0.as_ptr(),
                null_mut(),
            ));
            self.release(capsule);
            result
        }
    }

    /// Calls something with these arguments, which are used up.
    pub fn call(&self, function: Object, arguments: &[Result<Object, String>]) -> Result<Object, String> {
        let arguments = self.tuple(arguments)?;
        // SAFETY: a live object and a tuple.
        let result = unsafe { (self.api.PyObject_CallObject)(function.0.as_ptr(), arguments.0.as_ptr()) };
        self.release(arguments);
        self.object(result)
    }

    pub fn nothing(&self) -> Result<Object, String> {
        // what `None` is stands in no function; an empty tuple does as well
        self.tuple(&[])
    }

    pub fn integer(&self, value: i64) -> Result<Object, String> {
        // SAFETY: gives a new number or null.
        self.object(unsafe { (self.api.PyLong_FromLongLong)(value) })
    }

    pub fn text(&self, value: &str) -> Result<Object, String> {
        // SAFETY: as many bytes as said, in UTF-8.
        self.object(unsafe {
            (self.api.PyUnicode_FromStringAndSize)(value.as_ptr().cast(), value.len() as isize)
        })
    }

    pub fn bytes(&self, value: &[u8]) -> Result<Object, String> {
        // SAFETY: as many bytes as said.
        self.object(unsafe {
            (self.api.PyBytes_FromStringAndSize)(value.as_ptr().cast(), value.len() as isize)
        })
    }

    pub fn tuple(&self, items: &[Result<Object, String>]) -> Result<Object, String> {
        // SAFETY: a tuple of that size, every place of which is filled once; it takes the references.
        unsafe {
            let tuple = self.object((self.api.PyTuple_New)(items.len() as isize))?;
            for (index, item) in items.iter().enumerate() {
                let item = item.clone()?;
                (self.api.PyTuple_SetItem)(tuple.0.as_ptr(), index as isize, item.0.as_ptr());
            }
            Ok(tuple)
        }
    }

    pub fn list(&self, items: &[Result<Object, String>]) -> Result<Object, String> {
        // SAFETY: as for the tuple.
        unsafe {
            let list = self.object((self.api.PyList_New)(items.len() as isize))?;
            for (index, item) in items.iter().enumerate() {
                let item = item.clone()?;
                (self.api.PyList_SetItem)(list.0.as_ptr(), index as isize, item.0.as_ptr());
            }
            Ok(list)
        }
    }

    fn put(&self, dictionary: Object, name: &str, value: Result<Object, String>) -> Result<(), String> {
        let value = value?;
        let key = self.text(name)?;
        // SAFETY: live objects; the dictionary takes references of its own.
        let result =
            unsafe { (self.api.PyDict_SetItem)(dictionary.0.as_ptr(), key.0.as_ptr(), value.0.as_ptr()) };
        self.release(key);
        self.release(value);
        if result == 0 { Ok(()) } else { Err(self.error()) }
    }

    /// The dictionary a script gets, filled in the order of the original.
    pub fn dictionary(&self, values: &Values) -> Result<Object, String> {
        // SAFETY: gives a new dictionary or null.
        let dictionary = self.object(unsafe { (self.api.PyDict_New)() })?;
        let mut order: Vec<_> = values.iter().collect();
        order.sort_by_key(|(_, value)| value.rank());
        for (name, value) in order {
            let value = match value {
                // SAFETY: gives a new number or null.
                Value::Float(value) => self.object(unsafe { (self.api.PyFloat_FromDouble)(*value) }),
                Value::Integer(value) => self.integer(*value),
                // SAFETY: as above.
                Value::Bool(value) => self.object(unsafe { (self.api.PyBool_FromLong)((*value).into()) }),
                Value::Text(value) => self.text(value),
                Value::Points(points) => {
                    let points: Vec<_> = points
                        .iter()
                        .map(|point| {
                            self.tuple(&point.map(|value| {
                                // SAFETY: as above.
                                self.object(unsafe { (self.api.PyFloat_FromDouble)(value.into()) })
                            }))
                        })
                        .collect();
                    self.list(&points)
                }
            };
            self.put(dictionary, name, value)?;
        }
        Ok(dictionary)
    }

    fn text_of(&self, raw: Raw) -> Option<String> {
        let mut size = 0;
        // SAFETY: gives a pointer into the live text, or null with an error if it isn't one.
        unsafe {
            let start = (self.api.PyUnicode_AsUTF8AndSize)(raw, &mut size);
            if start.is_null() {
                self.forget_error();
                return None;
            }
            let bytes = std::slice::from_raw_parts(start.cast::<u8>(), usize::try_from(size).ok()?);
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
    }

    fn number_of(&self, raw: Raw) -> Option<i64> {
        // SAFETY: a live object; -1 with an error if it isn't a number.
        let value = unsafe { (self.api.PyLong_AsLongLong)(raw) };
        if value == -1 {
            self.forget_error();
        }
        Some(value)
    }

    fn bytes_of<'o>(&self, raw: Raw) -> Option<&'o [u8]> {
        let mut start = null_mut();
        let mut size = 0;
        // SAFETY: gives a pointer into the live object, which can't change, or an error if it isn't a `bytes`.
        unsafe {
            if (self.api.PyBytes_AsStringAndSize)(raw, &mut start, &mut size) != 0 {
                self.forget_error();
                return None;
            }
            Some(std::slice::from_raw_parts(
                start.cast::<u8>(),
                usize::try_from(size).ok()?,
            ))
        }
    }

    /// The items of a tuple, borrowed from it.
    pub fn items(&self, tuple: Object) -> Items<'_> {
        Items(
            Arguments {
                python: self,
                tuple: tuple.0.as_ptr(),
            },
            tuple,
        )
    }
}

/// The items of a tuple a script gave.
pub(super) struct Items<'p>(Arguments<'p>, Object);

impl Items<'_> {
    pub fn len(&self) -> usize {
        // SAFETY: a live object; -1 with an error if it isn't a tuple.
        let size = unsafe { (self.0.python.api.PyTuple_Size)(self.1.0.as_ptr()) };
        usize::try_from(size).unwrap_or_else(|_| {
            self.0.python.forget_error();
            0
        })
    }

    pub fn text(&self, index: usize) -> Option<String> {
        self.0.text(index)
    }

    pub fn number(&self, index: usize) -> Option<i64> {
        self.0.number(index)
    }

    pub fn bytes(&self, index: usize) -> Option<&[u8]> {
        self.0.bytes(index)
    }

    /// The texts of a list; what isn't a text is left out.
    pub fn texts(&self, index: usize) -> Vec<String> {
        let Some(list) = self.0.raw(index) else {
            return Vec::new();
        };
        let api = &self.0.python.api;
        // SAFETY: a live object; the items are borrowed from it, and nothing runs meanwhile which could change it.
        unsafe {
            let size = (api.PyList_Size)(list);
            if size < 0 {
                self.0.python.forget_error();
            }
            (0..size.max(0))
                .filter_map(|index| {
                    let item = (api.PyList_GetItem)(list, index);
                    if item.is_null() {
                        None
                    } else {
                        self.0.python.text_of(item)
                    }
                })
                .collect()
        }
    }
}

#[cfg(windows)]
fn open(library: &Path) -> Result<Library, String> {
    use libloading::os::windows;
    // its own libraries lie beside it; no other folder is looked into
    let flags = windows::LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | windows::LOAD_LIBRARY_SEARCH_SYSTEM32;
    // SAFETY: the interpreter of the player's installation, which only sets itself up when it is loaded.
    unsafe { windows::Library::load_with_flags(library, flags) }
        .map(Into::into)
        .map_err(|error| format!("{error:?}"))
}

#[cfg(unix)]
fn open(library: &Path) -> Result<Library, String> {
    use libloading::os::unix;
    // the modules in C look for the functions of the interpreter among those of the process
    // SAFETY: as on Windows.
    unsafe { unix::Library::open(Some(library), unix::RTLD_NOW | unix::RTLD_GLOBAL) }
        .map(Into::into)
        .map_err(|error| format!("{error:?}"))
}
