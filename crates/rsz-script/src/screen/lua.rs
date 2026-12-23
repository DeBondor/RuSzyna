// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luaprogram.cpp
//! The screens in Lua, each in a state of its own.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mlua::{
    AnyUserData, FromLuaMulti, Function, IntoLuaMulti, Lua, MultiValue, Table, UserData, UserDataFields,
    Value,
};
use rsz_core::Rng;
use rsz_pyhost::Values;

use super::drawing::{Canvas, Font, Glyph, Rgb, sprite};
use super::files::ScriptPlace;
use super::{Drawn, MAX_SIDE, Output, Picture, PostStep, ScreenError, ScreenKind, ScreenLimits, in_order};
use crate::lua::arguments::{Answer, Arguments, Failure, results};
use crate::lua::guard::{Guard, Held, collector_off};
use crate::lua::host::{decode, error_text, make};
use crate::lua::{Log, LogLine, compile, sandbox};

/// So many steps wait on an image; with more they are done.
const MAX_STEPS: usize = 8;

/// An image of a script: what was drawn on it, and what it asked for and isn't done yet. The steps of the image which is shown
/// may be left to the renderer; those of one the script goes on to read or to draw on, or with, are done then.
struct Image {
    canvas: Canvas,
    steps: Vec<PostStep>,
    _held: Held,
}

struct FontObject {
    font: Font,
    _held: Held,
}

struct Sprite {
    glyph: Glyph,
    _held: Held,
}

macro_rules! object {
    ($type:ty, $name:literal) => {
        impl UserData for $type {
            fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
                // the methods are functions of screen.lua, which raise their errors at the line of the script
                fields.add_meta_field_with("__index", |lua| lua.named_registry_value::<Table>($name));
            }
        }
    };
}

const IMAGES: &str = "eu07.image";
const FONTS: &str = "eu07.font";
const SPRITES: &str = "eu07.sprite";
object!(Image, "eu07.image");
object!(FontObject, "eu07.font");
object!(Sprite, "eu07.sprite");

impl Image {
    fn size(&self) -> (usize, usize) {
        let drawn = (self.canvas.width(), self.canvas.height());
        self.steps.iter().fold(drawn, |size, step| step.size_after(size))
    }

    /// The image with its steps done.
    fn done(&mut self) -> &mut Canvas {
        for step in std::mem::take(&mut self.steps) {
            let (width, height) = (self.canvas.width(), self.canvas.height());
            let (new_width, new_height) = step.size_after((width, height));
            // the sizes were looked at when the step was asked for
            if let Some(canvas) = step
                .apply(self.canvas.pixels(), width, height)
                .and_then(|pixels| Canvas::of_pixels(new_width, new_height, pixels))
            {
                self.canvas = canvas;
            }
        }
        &mut self.canvas
    }

    /// How much work its steps are, in instructions.
    fn cost(&self) -> u64 {
        let mut size = (self.canvas.width(), self.canvas.height());
        let mut cost = 0;
        for step in &self.steps {
            let before = area(size);
            let height = size.1;
            size = step.size_after(size);
            cost += match step {
                PostStep::Led { bloom: true } => before * 16,
                PostStep::Led { bloom: false } => before,
                PostStep::Resize { width, .. } => before + area((*width, height)) + area(size) * 2,
            };
        }
        cost
    }
}

fn area((width, height): (usize, usize)) -> u64 {
    width as u64 * height as u64
}

/// Bytes of an image as it is drawn, and as its steps leave it.
fn bytes_of(drawn: (usize, usize), finished: (usize, usize)) -> usize {
    let finished = if drawn == finished { 0 } else { area(finished) };
    (area(drawn) + finished) as usize * 4
}

macro_rules! operations {
    ($($operation:ident $name:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Operation { $($operation),* }
        const OPERATIONS: &[(Operation, &str)] = &[$((Operation::$operation, $name)),*];
    };
}

operations! {
    NewImage "image",
    LoadFont "font",
    LoadSprite "sprite",
    Time "time",
    Log "log",
    Command "command",
    ReadFile "read_file",
    Include "include",
    ImageWidth "image.width",
    ImageHeight "image.height",
    Fill "image.fill",
    Set "image.set",
    Get "image.get",
    FillRect "image.fill_rect",
    DrawText "image.draw_text",
    DrawTextRight "image.draw_text_right",
    DrawTextCentered "image.draw_text_centered",
    DrawSprite "image.draw_sprite",
    DrawImage "image.draw_image",
    LedPost "image.led_post",
    Resize "image.resize",
    Copy "image.copy",
    FontHeight "font.height",
    TextWidth "font.text_width",
    SpriteWidth "sprite.width",
    SpriteHeight "sprite.height",
}

/// What the functions of a screen work with.
struct Api {
    place: ScriptPlace,
    kind: ScreenKind,
    guard: Guard,
    power: Function,
    output: Output,
    now: f64,
    /// A picture is being drawn: commands are taken.
    is_drawing: bool,
}

fn whole(value: usize) -> Value {
    Value::Number(value as f64)
}

/// A colour: `{ r, g, b }`, each 0 to 255.
fn color(arguments: &Arguments, index: usize) -> Result<Rgb, Failure> {
    let Value::Table(table) = arguments.value(index) else {
        return Err(arguments.expected(index, "table"));
    };
    let mut color = [0; 3];
    for (channel, place) in color.iter_mut().zip(1..) {
        *channel = match table.raw_get::<Value>(place)? {
            Value::Integer(value) => value.clamp(0, 255) as u8,
            // `as` keeps to the limits
            Value::Number(value) => value as u8,
            Value::String(text) => crate::lua::number::parse(&text.as_bytes())
                .ok_or_else(|| arguments.bad(index, "a colour is { r, g, b }"))?
                as u8,
            _ => return Err(arguments.bad(index, "a colour is { r, g, b }")),
        };
    }
    Ok(color)
}

fn object<T: 'static>(arguments: &Arguments, index: usize, name: &str) -> Result<AnyUserData, Failure> {
    match arguments.value(index) {
        Value::UserData(object) if object.is::<T>() => Ok(object),
        _ => Err(arguments.expected(index, name)),
    }
}

fn side(arguments: &Arguments, index: usize) -> Result<usize, Failure> {
    let side = usize::try_from(arguments.whole(index)?).unwrap_or(0);
    if (1..=MAX_SIDE).contains(&side) {
        Ok(side)
    } else {
        Err(arguments.bad(index, &format!("between 1 and {MAX_SIDE}")))
    }
}

fn is_true(value: &Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

impl Api {
    fn call(&mut self, lua: &Lua, number: usize, arguments: MultiValue) -> mlua::Result<MultiValue> {
        let Some(&(operation, name)) = number.checked_sub(1).and_then(|index| OPERATIONS.get(index)) else {
            return Err(mlua::Error::runtime("no such operation"));
        };
        // `image:width()` is about `width`
        let name = name.rsplit('.').next().unwrap_or(name);
        let arguments = Arguments::new(lua, name, arguments);
        results(lua, self.perform(lua, operation, &arguments))
    }

    fn hold(&self, lua: &Lua, bytes: usize) -> Result<Held, Failure> {
        self.guard.hold(lua, bytes).map_err(Failure::Script)
    }

    /// Counts work which is done here, where the instructions of Lua aren't counted. What is too much is noticed when Lua goes on.
    fn charge(&self, instructions: u64) {
        self.guard.charge(instructions);
    }

    /// The image, with its steps done, for some work on it.
    fn with_image<T>(
        &self,
        arguments: &Arguments,
        index: usize,
        work: impl FnOnce(&mut Canvas) -> T,
    ) -> Result<T, Failure> {
        let object = object::<Image>(arguments, index, IMAGES)?;
        let mut image = object.borrow_mut::<Image>()?;
        self.charge(image.cost());
        Ok(work(image.done()))
    }

    fn png(&self, path: &mlua::LuaString) -> Option<(usize, usize, Vec<u8>)> {
        let file = self.place.read(&[&*path.as_bytes(), b".png"].concat())?;
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(file), image::ImageFormat::Png);
        // a small file may say it is an image of gigabytes
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_SIDE as u32);
        limits.max_image_height = Some(MAX_SIDE as u32);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().ok()?.into_rgba8();
        let (width, height) = (image.width() as usize, image.height() as usize);
        self.charge(area((width, height)) / 4);
        Some((width, height, image.into_raw()))
    }

    fn perform(&mut self, lua: &Lua, operation: Operation, arguments: &Arguments) -> Answer {
        let not_found = |kind: &str, path: &mlua::LuaString| {
            let path = decode(&path.as_bytes());
            Failure::Script(format!("{kind} \"{path}\" not found below the script's folder"))
        };
        match operation {
            Operation::NewImage => {
                let size = (side(arguments, 1)?, side(arguments, 2)?);
                let color = match arguments.value(3) {
                    Value::Nil => [0; 3],
                    _ => color(arguments, 3)?,
                };
                self.charge(area(size) / 16);
                self.give_image(lua, size, Vec::new(), || Canvas::new(size.0, size.1, color))
            }
            Operation::LoadFont => {
                let path = arguments.bytes(1)?;
                let description = self.place.read(&[&*path.as_bytes(), b".txt"].concat());
                let (Some((width, height, pixels)), Some(description)) = (self.png(&path), description)
                else {
                    return Err(not_found("font", &path));
                };
                let held = self.hold(lua, width * height)?;
                let font = Font::parse(&pixels, width, height, &description)
                    .ok_or_else(|| not_found("font", &path))?;
                Ok(vec![Value::UserData(
                    lua.create_userdata(FontObject { font, _held: held })?,
                )])
            }
            Operation::LoadSprite => {
                let path = arguments.bytes(1)?;
                let (width, height, pixels) = self.png(&path).ok_or_else(|| not_found("sprite", &path))?;
                let held = self.hold(lua, width * height)?;
                let glyph = sprite(&pixels, width, height).ok_or_else(|| not_found("sprite", &path))?;
                Ok(vec![Value::UserData(
                    lua.create_userdata(Sprite { glyph, _held: held })?,
                )])
            }
            Operation::Time => Ok(vec![Value::Number(self.now)]),
            Operation::Log => {
                self.output.log(&decode(&arguments.bytes(1)?.as_bytes()));
                Ok(vec![])
            }
            Operation::Command => {
                let name = decode(&arguments.bytes(1)?.as_bytes());
                let parameters = [arguments.whole_or(2, 0)?, arguments.whole_or(3, 0)?];
                if self.is_drawing {
                    self.output.command(self.kind, &name, parameters);
                }
                Ok(vec![])
            }
            Operation::ReadFile => {
                let contents = self.place.read(&arguments.bytes(1)?.as_bytes());
                self.charge(1000 + contents.as_ref().map_or(0, |contents| contents.len() as u64 / 16));
                Ok(vec![match contents {
                    Some(contents) => Value::String(lua.create_string(contents)?),
                    None => Value::Nil,
                }])
            }
            Operation::Include => {
                let path = arguments.bytes(1)?;
                let source = self
                    .place
                    .read(&path.as_bytes())
                    .ok_or_else(|| not_found("script", &path))?;
                self.charge(1000 + source.len() as u64);
                let name = format!("{}{}", self.place.folder, decode(&path.as_bytes()));
                let chunk = compile(lua, &self.power, &name, &source)
                    .map_err(|error| Failure::Script(error.to_string()))?;
                Ok(vec![Value::Function(chunk)])
            }
            Operation::ImageWidth | Operation::ImageHeight => {
                let image = object::<Image>(arguments, 1, IMAGES)?;
                let (width, height) = image.borrow::<Image>()?.size();
                Ok(vec![whole(if operation == Operation::ImageWidth {
                    width
                } else {
                    height
                })])
            }
            Operation::Fill => {
                let color = color(arguments, 2)?;
                let work = self.with_image(arguments, 1, |image| {
                    image.fill(color);
                    area((image.width(), image.height()))
                })?;
                self.charge(work / 16);
                Ok(vec![])
            }
            Operation::Set => {
                let (x, y) = (arguments.whole(2)?, arguments.whole(3)?);
                let color = color(arguments, 4)?;
                self.with_image(arguments, 1, |image| image.set(x.into(), y.into(), color))?;
                Ok(vec![])
            }
            Operation::Get => {
                let (x, y) = (arguments.whole(2)?, arguments.whole(3)?);
                let color = self.with_image(arguments, 1, |image| image.get(x.into(), y.into()))?;
                Ok(color.map(|channel| Value::Number(channel.into())).to_vec())
            }
            Operation::FillRect => {
                let [x, y, width, height] = [2, 3, 4, 5].map(|index| arguments.whole(index).map(i64::from));
                let (x, y, width, height) = (x?, y?, width?, height?);
                let color = color(arguments, 6)?;
                let work = self.with_image(arguments, 1, |image| {
                    image.fill_rect(x, y, width, height, color);
                    // no more than there is
                    let columns = width.clamp(0, image.width() as i64) as u64;
                    columns * height.clamp(0, image.height() as i64) as u64
                })?;
                self.charge(work / 16);
                Ok(vec![])
            }
            Operation::DrawText | Operation::DrawTextRight | Operation::DrawTextCentered => {
                self.draw_text(operation, arguments)
            }
            Operation::DrawSprite => {
                let sprite = object::<Sprite>(arguments, 2, SPRITES)?;
                let (x, y) = (arguments.whole(3)?, arguments.whole(4)?);
                let color = color(arguments, 5)?;
                let sprite = sprite.borrow::<Sprite>()?;
                self.charge(area((sprite.glyph.width(), sprite.glyph.height())) / 4);
                self.with_image(arguments, 1, |image| {
                    image.draw_glyph(&sprite.glyph, x.into(), y.into(), color)
                })?;
                Ok(vec![])
            }
            Operation::DrawImage => {
                let (target, source) = (
                    object::<Image>(arguments, 1, IMAGES)?,
                    object::<Image>(arguments, 2, IMAGES)?,
                );
                let (x, y) = (arguments.whole(3)?, arguments.whole(4)?);
                // an image may be drawn on itself
                let copy;
                let other;
                let source = if target == source {
                    copy = self.with_image(arguments, 2, |image| image.clone())?;
                    &copy
                } else {
                    let mut image = source.borrow_mut::<Image>()?;
                    self.charge(image.cost());
                    image.done();
                    other = image;
                    &other.canvas
                };
                self.charge(area((source.width(), source.height())) / 16);
                self.with_image(arguments, 1, |image| image.draw_image(source, x.into(), y.into()))?;
                Ok(vec![])
            }
            Operation::LedPost => {
                let bloom = matches!(arguments.value(2), Value::Nil) || is_true(&arguments.value(2));
                let step = PostStep::Led { bloom };
                let image = object::<Image>(arguments, 1, IMAGES)?;
                let (width, height) = step.size_after(image.borrow::<Image>()?.size());
                if width > MAX_SIDE || height > MAX_SIDE {
                    return Err(arguments.bad(1, "too large"));
                }
                self.give_changed(lua, &image, Some(step))
            }
            Operation::Resize => {
                let image = object::<Image>(arguments, 1, IMAGES)?;
                let (width, height) = (side(arguments, 2)?, side(arguments, 3)?);
                self.give_changed(lua, &image, Some(PostStep::Resize { width, height }))
            }
            Operation::Copy => {
                let image = object::<Image>(arguments, 1, IMAGES)?;
                self.give_changed(lua, &image, None)
            }
            Operation::FontHeight => {
                let font = object::<FontObject>(arguments, 1, FONTS)?;
                Ok(vec![whole(font.borrow::<FontObject>()?.font.height())])
            }
            Operation::TextWidth => {
                let font = object::<FontObject>(arguments, 1, FONTS)?;
                let text = arguments.bytes(2)?;
                let spacing = arguments.whole_or(3, 1)?;
                self.charge(text.as_bytes().len() as u64);
                let width = font
                    .borrow::<FontObject>()?
                    .font
                    .text_width(&text.as_bytes(), spacing);
                Ok(vec![Value::Number(width as f64)])
            }
            Operation::SpriteWidth | Operation::SpriteHeight => {
                let sprite = object::<Sprite>(arguments, 1, SPRITES)?;
                let sprite = sprite.borrow::<Sprite>()?;
                Ok(vec![whole(if operation == Operation::SpriteWidth {
                    sprite.glyph.width()
                } else {
                    sprite.glyph.height()
                })])
            }
        }
    }

    /// `image:draw_text(font, x, y, text, color [, spacing])`: gives the x after the text.
    fn draw_text(&self, operation: Operation, arguments: &Arguments) -> Answer {
        let font = object::<FontObject>(arguments, 2, FONTS)?;
        let (x, y) = (i64::from(arguments.whole(3)?), i64::from(arguments.whole(4)?));
        let text = arguments.bytes(5)?;
        let color = color(arguments, 6)?;
        let spacing = arguments.whole_or(7, 1)?;
        let font = &font.borrow::<FontObject>()?.font;
        let text = text.as_bytes();
        let width = font.text_width(&text, spacing);
        self.charge(text.len() as u64 + width.unsigned_abs().saturating_mul(font.height() as u64) / 4);
        let x = match operation {
            Operation::DrawTextRight => x - width,
            Operation::DrawTextCentered => x - width / 2,
            _ => x,
        };
        let after = self.with_image(arguments, 1, |image| {
            image.draw_text(font, x, y, &text, color, spacing)
        })?;
        Ok(vec![Value::Number(after as f64)])
    }

    fn give_image(
        &self,
        lua: &Lua,
        drawn: (usize, usize),
        steps: Vec<PostStep>,
        canvas: impl FnOnce() -> Canvas,
    ) -> Answer {
        let finished = steps.iter().fold(drawn, |size, step| step.size_after(size));
        let held = self.hold(lua, bytes_of(drawn, finished))?;
        let image = Image {
            canvas: canvas(),
            steps,
            _held: held,
        };
        Ok(vec![Value::UserData(lua.create_userdata(image)?)])
    }

    /// A new image: the other one, a step further.
    fn give_changed(&self, lua: &Lua, image: &AnyUserData, step: Option<PostStep>) -> Answer {
        let mut image = image.borrow_mut::<Image>()?;
        if image.steps.len() >= MAX_STEPS {
            self.charge(image.cost());
            image.done();
        }
        let drawn = (image.canvas.width(), image.canvas.height());
        let steps = image.steps.iter().copied().chain(step).collect();
        self.charge(area(drawn) / 16);
        self.give_image(lua, drawn, steps, || image.canvas.clone())
    }
}

/// What the script is told, as a table: numbers, booleans and texts, and lists of points as lists of `{ x, y }`.
fn state(lua: &Lua, values: &Values) -> mlua::Result<Table> {
    use rsz_pyhost::Value as Told;
    let table = lua.create_table_with_capacity(0, values.len())?;
    for (name, value) in in_order(values) {
        match value {
            Told::Float(value) => table.raw_set(name, *value)?,
            Told::Integer(value) => table.raw_set(name, *value as f64)?,
            Told::Bool(value) => table.raw_set(name, *value)?,
            Told::Text(value) => table.raw_set(name, value.as_str())?,
            Told::Points(points) => {
                let list = lua.create_table_with_capacity(points.len(), 0)?;
                for &[x, y] in points {
                    list.raw_push(lua.create_sequence_from([f64::from(x), f64::from(y)])?)?;
                }
                table.raw_set(name, list)?;
            }
        }
    }
    Ok(table)
}

/// A screen in Lua.
pub(super) struct LuaScreen {
    lua: Lua,
    api: Arc<Mutex<Api>>,
    guard: Guard,
    limits: ScreenLimits,
    draw: Function,
    /// Bytes the images held after the last collection.
    held: usize,
}

impl LuaScreen {
    pub fn load(
        place: ScriptPlace,
        kind: ScreenKind,
        limits: ScreenLimits,
        now: f64,
        called_off: Arc<AtomicBool>,
        lines: &mut Vec<LogLine>,
    ) -> Result<Self, ScreenError> {
        let source = place.read_script().ok_or(ScreenError::Unreadable)?;
        let setup =
            |error: mlua::Error| ScreenError::Broken(format!("Lua can't be started: {}", error_text(&error)));
        let name = place.script.clone();
        let (mut screen, [start, read, prepare]) =
            Self::set_up(place, kind, limits, now, called_off).map_err(setup)?;
        let result = (|| {
            screen.start_call(now, false);
            let power = screen.api().power.clone();
            let chunk = compile(&screen.lua, &power, &name, &source)
                .map_err(|error| ScreenError::of_script("the script", error))?;
            let no_render =
                || ScreenError::Broken("the script has to return a table with a render function".to_owned());
            if !screen.enter::<bool>("the script", &start, chunk)? {
                return Err(no_render());
            }
            if !screen.enter::<bool>("reading render and init", &read, ())? {
                return Err(no_render());
            }
            screen.enter::<Value>("init", &prepare, ())
        })();
        lines.append(&mut screen.api().output.lines);
        result.map(|_| screen)
    }

    fn set_up(
        place: ScriptPlace,
        kind: ScreenKind,
        limits: ScreenLimits,
        now: f64,
        called_off: Arc<AtomicBool>,
    ) -> mlua::Result<(Self, [Function; 3])> {
        let guard = Guard::new(limits.memory, called_off);
        guard.start(limits.call);
        // what the prelude itself writes there isn't for a screen, which has its own limits
        let log = Arc::new(Mutex::new(Log::default()));
        // the same picture for the same script, on every machine
        let rng = Arc::new(Mutex::new(Rng::named(0, &place.script)));
        let (lua, kit) = sandbox(&guard, &log, &rng, limits.memory)?;
        let api = Arc::new(Mutex::new(Api {
            place,
            kind,
            guard: guard.clone(),
            power: kit.raw_get("power")?,
            output: Output::default(),
            now,
            is_drawing: false,
        }));
        let reach = api.clone();
        let host = make(&lua, move |lua, mut arguments: MultiValue| {
            let number = match arguments.pop_front() {
                Some(Value::Integer(number)) => usize::try_from(number).unwrap_or(0),
                _ => 0,
            };
            let mut api = reach.lock().unwrap_or_else(PoisonError::into_inner);
            api.call(lua, number, arguments)
        })?;
        let names = lua.create_sequence_from(OPERATIONS.iter().map(|(_, name)| *name))?;
        let prelude = lua.load(include_str!("screen.lua")).set_name("=eu07");
        type Parts = (Table, Table, Table, Function, Function, Function, Function);
        let (images, fonts, sprites, start, read, prepare, draw): Parts = prelude.call((kit, host, names))?;
        lua.set_named_registry_value(IMAGES, images)?;
        lua.set_named_registry_value(FONTS, fonts)?;
        lua.set_named_registry_value(SPRITES, sprites)?;
        guard.install(&lua)?;
        let screen = Self {
            lua,
            api,
            guard,
            limits,
            draw,
            held: 0,
        };
        Ok((screen, [start, read, prepare]))
    }

    fn api(&self) -> MutexGuard<'_, Api> {
        self.api.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start_call(&mut self, now: f64, is_drawing: bool) {
        self.guard.start(self.limits.call);
        let mut api = self.api();
        api.output.start_call();
        api.now = now;
        api.is_drawing = is_drawing;
    }

    /// Calls a function of the prelude, which gives the text of an error or nil and a result.
    fn enter<R: FromLuaMulti>(
        &mut self,
        part: &'static str,
        function: &Function,
        arguments: impl IntoLuaMulti,
    ) -> Result<R, ScreenError> {
        // each part has the whole budget
        self.guard.start(self.limits.call);
        let result = function.call::<(Option<mlua::LuaString>, MultiValue)>(arguments);
        if let Some(reason) = self.guard.stopped() {
            return Err(ScreenError::Stopped { part, reason });
        }
        let failed = |text| ScreenError::Failed { part, text };
        match result {
            Ok((None, result)) => collector_off(&self.lua, || R::from_lua_multi(result, &self.lua))
                .map_err(|error| failed(error_text(&error))),
            Ok((Some(text), _)) => Err(failed(decode(&text.as_bytes()))),
            Err(error) => Err(failed(error_text(&error))),
        }
    }

    pub fn render(
        &mut self,
        values: &Values,
        now: f64,
        lines: &mut Vec<LogLine>,
    ) -> Result<Drawn, ScreenError> {
        self.start_call(now, true);
        let result = self.draw(values);
        let mut api = self.api();
        lines.append(&mut api.output.lines);
        let commands = std::mem::take(&mut api.output.commands);
        drop(api);
        let picture = result?;
        self.collect();
        Ok(Drawn { picture, commands })
    }

    fn draw(&mut self, values: &Values) -> Result<Option<Picture>, ScreenError> {
        let table =
            collector_off(&self.lua, || state(&self.lua, values)).map_err(|error| ScreenError::Failed {
                part: "render",
                text: error_text(&error),
            })?;
        let draw = self.draw.clone();
        match self.enter::<Value>("render", &draw, table)? {
            Value::Nil => Ok(None),
            Value::UserData(object) if object.is::<Image>() => {
                let image = object.borrow::<Image>().map_err(|error| ScreenError::Failed {
                    part: "render",
                    text: error_text(&error),
                })?;
                Ok(Some(Picture {
                    width: image.canvas.width(),
                    height: image.canvas.height(),
                    pixels: image.canvas.pixels().to_vec(),
                    steps: image.steps.clone(),
                }))
            }
            _ => Err(ScreenError::Broken(
                "render has to return an image or nil".to_owned(),
            )),
        }
    }

    /// The images of the pictures before are garbage by now, and Lua doesn't know how large they are.
    fn collect(&mut self) {
        if self.guard.objects() > self.held * 2 + (1 << 20) {
            let _ = self.lua.gc_collect();
            self.held = self.guard.objects();
        }
    }
}
